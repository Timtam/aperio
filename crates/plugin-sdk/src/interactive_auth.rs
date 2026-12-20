//! Helpers for the plugin's optional `interactive_auth` FFI
//! entry point.
//!
//! The C-ABI signature is:
//!
//! ```ignore
//! unsafe extern "C" fn aperio_plugin_interactive_auth(
//!     args_ptr: *const u8,
//!     args_len: usize,
//! ) -> PluginCallResult
//! ```
//!
//! Plugins that need an OAuth dance (or any other interactive
//! setup step the user has to drive through) export this
//! alongside the lifecycle exports. The host's
//! [`plugin_core::PluginManager::interactive_auth`] does a
//! libloading symbol lookup at plugin-load time + caches the
//! result; plugins that don't export the symbol just have the
//! capability marked as unavailable.
//!
//! [`interactive_auth_with`] is the helper for the OAuth-style
//! case: it spins up a one-shot tokio runtime, hands the
//! supplied args JSON to the plugin author's async closure, +
//! marshals the resulting credential blob (on success) or
//! [`AuthFailure`] (on failure) back across the FFI boundary.
//! `declare_interactive_auth!` emits the `#[no_mangle]` wrapper
//! that calls into [`interactive_auth_with`] from the
//! aperio_plugin_interactive_auth symbol the host looks up.

use std::future::Future;

use plugin_core::ffi::{
    PluginCallResult, PLUGIN_CALL_ERR_INTERNAL, PLUGIN_CALL_ERR_INVALID, PLUGIN_CALL_OK,
};

use crate::panic_guard::guarded;
use crate::response::{bytes_to_response, error_response, write_error_response};
use crate::runtime::PluginRuntime;

/// Why a sign-in failed: the core error it ends in, which crosses as its
/// error object (plugin ABI 6). A bare text is a refused sign-in
/// (`Authentication`), so `?` on a `Result<_, String>` keeps working in a
/// handler; [`crate::auth_error`] names a phase's failure, its facts kept.
#[derive(Debug)]
pub struct AuthFailure(pub cal_core::Error);

impl From<cal_core::Error> for AuthFailure {
    fn from(err: cal_core::Error) -> Self {
        Self(err)
    }
}

impl From<String> for AuthFailure {
    fn from(text: String) -> Self {
        Self(cal_core::Error::Authentication(text))
    }
}

impl From<&str> for AuthFailure {
    fn from(text: &str) -> Self {
        Self::from(text.to_string())
    }
}

/// Drive an OAuth-style interactive flow on a fresh one-shot
/// tokio runtime + marshal the result into the
/// [`PluginCallResult`] the host expects.
///
/// `handler` takes the args JSON as `&str` and returns the
/// credential blob the host should store opaquely (typically a
/// JSON-encoded TokenSet). An [`Err`] flows back as the error
/// object of its core error — a text as a refused sign-in, the
/// kind most OAuth failures fall under (revoked consent,
/// browser-closed timeout, …).
///
/// The runtime gets dropped at the end of the call —
/// shutdown_background means we don't block the caller; the
/// browser-tab listener is teardown-safe.
///
/// # Safety
///
/// `args_ptr` + `args_len` must describe a buffer of JSON bytes
/// the host owns for the duration of the call (which the
/// PluginManager's spawn_blocking wrapper guarantees).
pub unsafe fn interactive_auth_with<F, Fut>(
    args_ptr: *const u8,
    args_len: usize,
    handler: F,
) -> PluginCallResult
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Vec<u8>, AuthFailure>>,
{
    // The WHOLE body, author closure and argument decoding alike, runs
    // inside the catch: a panic before the handler is reached aborts just
    // as hard as one inside it.
    guarded(|| {
        let args_bytes: &[u8] = if args_ptr.is_null() || args_len == 0 {
            &[]
        } else {
            // SAFETY: host contract — pointer is valid for `args_len`
            // bytes for the duration of the call.
            std::slice::from_raw_parts(args_ptr, args_len)
        };
        // Copy into an owned String before handing to the handler.
        // Passing `&str` here would force the async closure's
        // returned future to borrow from a stack-local — Rust's
        // lifetime checker can't see through the FnOnce + Future
        // combination, so the cleanest API is just to give the
        // handler ownership.
        let json_str = match std::str::from_utf8(args_bytes) {
            Ok(s) => s.to_string(),
            Err(_) => {
                return error_response(
                    PLUGIN_CALL_ERR_INVALID,
                    "interactive_auth args are not valid UTF-8",
                )
            }
        };
        let runtime = match PluginRuntime::new() {
            Ok(r) => r,
            Err(err) => {
                return error_response(PLUGIN_CALL_ERR_INTERNAL, &format!("build runtime: {err}"))
            }
        };
        match runtime.block_on(handler(json_str)) {
            Ok(blob) => bytes_to_response(PLUGIN_CALL_OK, blob),
            Err(AuthFailure(err)) => write_error_response(&err.to_write_error()),
        }
    })
}

/// The OAuth CSRF check every OAuth plugin runs before its token exchange:
/// the state that came back on the redirect must equal the one issued at
/// authorize.
///
/// Fails CLOSED — an absent or empty value on either side is a rejection, not a
/// skip. This guards token minting and account creation, which is precisely
/// where a permissive check would be worth attacking.
pub fn verify_oauth_state(issued: Option<&str>, returned: Option<&str>) -> Result<(), String> {
    let issued = issued.unwrap_or_default().trim();
    let returned = returned.unwrap_or_default().trim();
    if issued.is_empty() || returned.is_empty() || issued != returned {
        return Err("OAuth state mismatch (possible CSRF) — aborting".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a matching, non-blank pair passes; a missing, blank or different
    /// state on either side fails.
    #[test]
    fn oauth_state_check_fails_closed() {
        assert!(verify_oauth_state(Some("s-1"), Some("s-1")).is_ok());
        assert!(verify_oauth_state(Some(" s-1 "), Some("s-1")).is_ok());
        for (issued, returned) in [
            (Some("s-1"), Some("s-2")),
            (Some("s-1"), None),
            (None, Some("s-1")),
            (None, None),
            (Some(""), Some("")),
            (Some("  "), Some("  ")),
        ] {
            assert!(
                verify_oauth_state(issued, returned).is_err(),
                "{issued:?} / {returned:?} must fail"
            );
        }
    }

    /// Round-trip via the typed-closure shim: bytes in, bytes
    /// out, status OK.
    #[test]
    fn ok_closure_yields_ok_payload() {
        let args = br#"{"client_id":"alice"}"#;
        let mut result = unsafe {
            interactive_auth_with(args.as_ptr(), args.len(), |json| async move {
                assert_eq!(json, r#"{"client_id":"alice"}"#);
                Ok(b"refresh-token-bytes".to_vec())
            })
        };
        assert_eq!(result.status, plugin_core::ffi::PLUGIN_CALL_OK);
        let bytes = unsafe { result.payload.as_slice() };
        assert_eq!(bytes, b"refresh-token-bytes");
        unsafe { result.payload.free_in_place() };
    }

    /// A text from the closure surfaces as a refused sign-in, the text as
    /// its detail — what the host's `InteractiveAuthError::Plugin` reads
    /// back; a core error as the object of its own kind (one that says
    /// more than its kind the host reads as `InteractiveAuthError::Provider`).
    #[test]
    fn err_closure_yields_the_object_of_its_error() {
        use plugin_core::ffi::{PLUGIN_CALL_ERR_AUTH, PLUGIN_CALL_ERR_NETWORK};
        let args = b"";
        let mut result = unsafe {
            interactive_auth_with(args.as_ptr(), args.len(), |_| async move {
                Err::<Vec<u8>, AuthFailure>("user closed the consent screen".into())
            })
        };
        assert_eq!(result.status, PLUGIN_CALL_ERR_AUTH);
        let bytes = unsafe { result.payload.as_slice() };
        assert_eq!(
            std::str::from_utf8(bytes).unwrap(),
            r#"{"class":"auth","detail":"user closed the consent screen"}"#,
        );
        unsafe { result.payload.free_in_place() };
        let mut result = unsafe {
            interactive_auth_with(args.as_ptr(), args.len(), |_| async move {
                Err::<Vec<u8>, AuthFailure>(cal_core::Error::Network("reset".into()).into())
            })
        };
        assert_eq!(result.status, PLUGIN_CALL_ERR_NETWORK);
        let bytes = unsafe { result.payload.as_slice() };
        assert_eq!(bytes, br#"{"class":"network","detail":"reset"}"#);
        unsafe { result.payload.free_in_place() };
    }

    /// Non-UTF-8 args surface as PLUGIN_CALL_ERR_INVALID before
    /// the user's closure runs.
    #[test]
    fn non_utf8_args_short_circuit_to_invalid() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CALLED: AtomicBool = AtomicBool::new(false);
        CALLED.store(false, Ordering::SeqCst);
        // 0xFF is invalid UTF-8 — `from_utf8` rejects it.
        let bad = &[0xFFu8];
        let mut result = unsafe {
            interactive_auth_with(bad.as_ptr(), bad.len(), |_| async move {
                CALLED.store(true, Ordering::SeqCst);
                Ok(Vec::new())
            })
        };
        assert!(
            !CALLED.load(Ordering::SeqCst),
            "closure must not run on non-UTF-8 args",
        );
        assert_eq!(result.status, PLUGIN_CALL_ERR_INVALID);
        unsafe { result.payload.free_in_place() };
    }
}
