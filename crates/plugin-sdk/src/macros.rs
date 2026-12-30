//! Macros that emit the FFI boilerplate plugin authors would
//! otherwise have to hand-roll.
//!
//! ## What's here
//!
//! - [`declare_lifecycle!`](crate::declare_lifecycle) — emits the crate-mangled descriptor
//!   accessors (`build_descriptor` + `DESTROY_FN`) over a
//!   `static AperioPlugin` pointing at the user-supplied metadata
//!   + vtable + open/close hooks. The `#[no_mangle]`
//!   `aperio_plugin_create` / `_destroy` C-ABI exports are emitted
//!   separately by [`declare_cdylib_exports!`](crate::declare_cdylib_exports) in the companion
//!   `*-cdylib` crate, so the `-plugin` rlibs can be statically
//!   linked (the mobile path) without colliding.
//!
//! ## What's NOT here
//!
//! A "full" `aperio_plugin_export!` that derives the vtable
//! straight from a struct's trait impls. That requires either a
//! proc-macro (separate crate + `syn`/`quote`/`proc-macro2`) or
//! a 400-line `macro_rules!` arm per trait — both add maintenance
//! burden out of proportion with the workspace size. The
//! existing bundled plugins hand-roll the vtable using
//! [`crate::response`] + [`crate::decode_args`]; if that
//! boilerplate ever gets painful we add a dedicated proc-macro
//! crate in its own phase.
//!
//! The vtable is parameter-typed, but in practice it is always
//! the outer [`plugin_core::AdapterVtable`] — that is what the
//! host casts `AperioPlugin.vtable` to, whatever the plugin
//! serves. Any `&'static` reference that outlives the plugin
//! works (trivially true for a `static` in the plugin crate).

/// Emit the crate-mangled descriptor accessors (`build_descriptor`
/// + `DESTROY_FN`) over a `static AperioPlugin` descriptor that the
/// host's [`plugin_core::manager::PluginManager`] reads at load
/// time. The `#[no_mangle]` `aperio_plugin_create` / `_destroy`
/// C-ABI exports live in the companion `*-cdylib` crate (via
/// [`declare_cdylib_exports!`](crate::declare_cdylib_exports)).
///
/// Arguments (named-call shape — order doesn't matter):
///   - `id` — UTF-8 + NUL-terminated reverse-DNS id. Must match
///     the `id` field of the sibling `plugin.json` manifest.
///   - `name` — display name; the Settings → Plugins UI shows
///     this verbatim.
///   - `version` — SemVer string matching `plugin.json`.
///   - `plugin_type` — the tag from §20.2: `"adapter"` for every
///     provider surface.
///   - `vtable` — path to the plugin's `static`
///     [`plugin_core::AdapterVtable`], one pointer per family it
///     serves. The macro casts it to `*mut c_void`; the host reads
///     it back as an `AdapterVtable` whatever the plugin serves.
///   - `open_instance` — path to a
///     `unsafe extern "C" fn(*const c_char) -> OpenInstanceResult`
///     the host fires once per account / connection. Use the
///     literal token `none` for process-global plugins that
///     don't carry per-instance state — the host then dispatches
///     vtable methods with a NULL instance handle.
///   - `close_instance` — counterpart for the teardown side,
///     `unsafe extern "C" fn(*mut c_void)`. `none` to skip
///     (only valid when `open_instance` is also `none`).
///
/// ## Memory ownership
///
/// All strings cross the FFI boundary as `&'static CStr` whose
/// backing storage lives in the plugin's `static` data. The
/// host MUST NOT free them — the plugin's own `dlclose` (run by
/// the host's [`plugin_core::manager::LoadedPlugin::drop`])
/// reclaims everything when the library unloads.
///
/// ## Example
///
/// ```ignore
/// use plugin_sdk::declare_lifecycle;
///
/// static CALENDAR_VTABLE: plugin_core::CalendarVtable = /* … */;
/// static ADAPTER_VTABLE: plugin_core::AdapterVtable = plugin_core::AdapterVtable {
///     calendar: &CALENDAR_VTABLE,
///     ..plugin_core::AdapterVtable::empty()
/// };
///
/// declare_lifecycle! {
///     id: "com.aperio.cal-adapter-local",
///     name: "Aperio Local",
///     version: "0.1.0",
///     plugin_type: "adapter",
///     vtable: ADAPTER_VTABLE,
///     open_instance: plugin_open_instance,
///     close_instance: plugin_close_instance,
/// }
/// ```
#[macro_export]
macro_rules! declare_lifecycle {
    (
        id: $id:literal,
        name: $name:literal,
        version: $version:literal,
        plugin_type: $plugin_type:literal,
        vtable: $vtable:path,
        open_instance: $open:tt,
        close_instance: $close:tt $(,)?
    ) => {
        // C-string literals give us &'static CStr, which
        // `.as_ptr()` turns into a stable `*const c_char` that
        // satisfies the ABI's "lives until aperio_plugin_destroy
        // returns" contract — the literal's storage is part of
        // the binary's .rodata.
        const __APERIO_PLUGIN_ID: &::std::ffi::CStr =
            match ::std::ffi::CStr::from_bytes_with_nul(concat!($id, "\0").as_bytes()) {
                Ok(s) => s,
                Err(_) => panic!("plugin id must not contain interior NUL"),
            };
        const __APERIO_PLUGIN_NAME: &::std::ffi::CStr =
            match ::std::ffi::CStr::from_bytes_with_nul(concat!($name, "\0").as_bytes()) {
                Ok(s) => s,
                Err(_) => panic!("plugin name must not contain interior NUL"),
            };
        const __APERIO_PLUGIN_VERSION: &::std::ffi::CStr =
            match ::std::ffi::CStr::from_bytes_with_nul(concat!($version, "\0").as_bytes()) {
                Ok(s) => s,
                Err(_) => panic!("plugin version must not contain interior NUL"),
            };
        const __APERIO_PLUGIN_TYPE: &::std::ffi::CStr =
            match ::std::ffi::CStr::from_bytes_with_nul(concat!($plugin_type, "\0").as_bytes()) {
                Ok(s) => s,
                Err(_) => panic!("plugin_type must not contain interior NUL"),
            };

        /// Internal: shared body behind `build_descriptor`. Spelled
        /// out as a named fn so both the typed Rust accessor below
        /// (used by `linked()` + static-link hosts that
        /// can't tolerate duplicate `#[no_mangle]` symbols across N
        /// linked plugin crates) and the cdylib shell's
        /// `#[no_mangle] aperio_plugin_create` export — which calls
        /// `build_descriptor()` — share the same implementation.
        unsafe fn __aperio_build_descriptor() -> *mut $crate::plugin_core::AperioPlugin {
            let descriptor = $crate::plugin_core::AperioPlugin {
                abi_version: $crate::plugin_core::ABI_VERSION,
                id: __APERIO_PLUGIN_ID.as_ptr(),
                name: __APERIO_PLUGIN_NAME.as_ptr(),
                version: __APERIO_PLUGIN_VERSION.as_ptr(),
                plugin_type: __APERIO_PLUGIN_TYPE.as_ptr(),
                open_instance: $crate::declare_lifecycle!(@open $open),
                close_instance: $crate::declare_lifecycle!(@close $close),
                vtable: &$vtable
                    as *const _
                    as *mut ::std::os::raw::c_void,
            };
            Box::into_raw(Box::new(descriptor))
        }

        /// Internal: shared body of `aperio_plugin_destroy`.
        unsafe extern "C" fn __aperio_destroy_descriptor(
            plugin: *mut $crate::plugin_core::AperioPlugin,
        ) {
            if plugin.is_null() {
                return;
            }
            let _ = Box::from_raw(plugin);
        }

        /// Typed Rust accessor for the plugin's descriptor. The
        /// `#[no_mangle] aperio_plugin_create` C-ABI export now
        /// lives in the companion `*-cdylib` crate (via
        /// `declare_cdylib_exports!`), so the `-plugin` rlibs can
        /// be statically linked into one binary (the mobile path)
        /// without colliding on the duplicate symbol. This
        /// crate-mangled accessor is what `linked()` and
        /// the cdylib shell both call.
        ///
        /// # Safety
        ///
        /// Builds a fresh descriptor; the returned pointer must
        /// eventually be passed back to [`DESTROY_FN`].
        pub unsafe fn build_descriptor() -> *mut $crate::plugin_core::AperioPlugin {
            __aperio_build_descriptor()
        }

        /// Typed destroy fn-pointer that pairs with
        /// [`build_descriptor`]; the matching `#[no_mangle]
        /// aperio_plugin_destroy` export lives in the companion
        /// `*-cdylib` crate.
        pub const DESTROY_FN: unsafe extern "C" fn(
            *mut $crate::plugin_core::AperioPlugin,
        ) = __aperio_destroy_descriptor;
    };

    // ── Internal helper arms ─────────────────────────────────
    //
    // `open_instance` / `close_instance` accept either a fn path
    // or the literal token `none`. We turn `none` into None and
    // a fn name into Some(fn_name). The differing signatures
    // (open takes config_json + returns OpenInstanceResult,
    // close takes the opaque handle) need two helper arms.
    (@open none) => { None };
    (@open $fn:path) => {
        Some(
            $fn as unsafe extern "C" fn(
                *const ::std::os::raw::c_char,
            ) -> $crate::plugin_core::OpenInstanceResult,
        )
    };
    (@close none) => { None };
    (@close $fn:path) => {
        Some($fn as unsafe extern "C" fn(*mut ::std::os::raw::c_void))
    };
}

/// Write `pub fn linked()`: this plugin for an app that builds it in instead of loading it.
/// It names the manifest and the optional exports the crate declares; the app hands the
/// answer to [`PluginManager::register_linked`](plugin_core::PluginManager::register_linked).
///
/// ```ignore
/// plugin_sdk::declare_linked! {
///     manifest: MANIFEST,
///     interactive_auth: yes,
/// }
/// ```
///
/// The optional lines are those of [`declare_cdylib_exports!`](crate::declare_cdylib_exports),
/// in the same order, each with `yes`. What the crate does not declare is left out.
#[macro_export]
macro_rules! declare_linked {
    (
        manifest: $manifest:path
        $(, interactive_auth: $ia:tt)?
        $(, discover: $disc:tt)?
        $(, probe_host_key: $probe:tt)?
        $(, strings: $strings:tt)?
        $(, import_file: $import:tt)?
        $(,)?
    ) => {
        /// This plugin, for an app that has it built in.
        pub fn linked() -> $crate::plugin_core::manager::LinkedPlugin {
            #[allow(unused_mut)]
            let mut hooks = $crate::plugin_core::manager::StaticHooks::default();
            $( $crate::declare_linked!(@yes $ia); hooks.interactive_auth_fn = Some(__aperio_interactive_auth_impl); )?
            $( $crate::declare_linked!(@yes $disc); hooks.discover_fn = Some(__aperio_discover_impl); )?
            $( $crate::declare_linked!(@yes $probe); hooks.probe_host_key_fn = Some(__aperio_probe_host_key_impl); )?
            $( $crate::declare_linked!(@yes $strings); hooks.strings_fn = Some(__aperio_strings_impl); )?
            $( $crate::declare_linked!(@yes $import); hooks.import_file_fn = Some(__aperio_import_file_impl); )?
            // SAFETY: all of it is this crate's, and `DESTROY_FN` frees what
            // `build_descriptor` made.
            unsafe {
                $crate::plugin_core::manager::LinkedPlugin::new(
                    $manifest,
                    build_descriptor,
                    DESTROY_FN,
                    hooks,
                )
            }
        }
    };
    (@yes yes) => {};
}

/// Emit the optional
/// `aperio_plugin_interactive_auth` symbol — the OAuth-style
/// setup entry point the host's
/// [`plugin_core::PluginManager::interactive_auth`] looks up
/// via libloading.
///
/// The plugin author writes a single typed handler. Its error is an
/// [`AuthFailure`](crate::AuthFailure): a bare text is a refused sign-in, and
/// [`auth_error`](crate::auth_error) names a phase's core error, or keeps one
/// that says more than its kind (a busy token endpoint).
///
/// ```ignore
/// async fn run_oauth(json: String) -> Result<Vec<u8>, plugin_sdk::AuthFailure> {
///     let cfg: MyAuthConfig = serde_json::from_str(&json)
///         .map_err(|e| e.to_string())?;
///     let tokens = my_oauth_runner(&cfg.client_id, &cfg.client_secret)
///         .await
///         .map_err(|e| plugin_sdk::auth_error("My OAuth", e))?;
///     Ok(serde_json::to_vec(&tokens).unwrap())
/// }
///
/// plugin_sdk::declare_interactive_auth! {
///     handler: run_oauth,
/// }
/// ```
///
/// The macro generates the crate-mangled typed twin that adapts
/// the raw FFI args + spins up the plugin's tokio runtime via
/// [`crate::interactive_auth::interactive_auth_with`]. The
/// matching `#[no_mangle] aperio_plugin_interactive_auth` C-ABI
/// export is emitted by [`declare_cdylib_exports!`](crate::declare_cdylib_exports) in the
/// companion `*-cdylib` crate.
///
/// At most one `declare_interactive_auth!` invocation per crate —
/// the cdylib shell would otherwise emit two copies of
/// `aperio_plugin_interactive_auth` and collide at link time,
/// same as `declare_lifecycle!`'s create/destroy exports.
///
/// ## Memory ownership
///
/// `args_ptr` + `args_len` is a host-owned byte buffer valid for
/// the duration of the call. The returned payload bytes are
/// plugin-allocated; the host drains them via the response's
/// `free` fn-pointer right after copying — see
/// [`crate::response::bytes_to_response`] for the contract.
#[macro_export]
macro_rules! declare_interactive_auth {
    (handler: $handler:path $(,)?) => {
        /// Typed twin of the `aperio_plugin_interactive_auth`
        /// C-ABI export. Crate-mangled, so N `-plugin` rlibs can
        /// be statically linked (the mobile path) without
        /// colliding; the companion `*-cdylib` crate re-exports
        /// it as `#[no_mangle]` via [`declare_cdylib_exports!`].
        ///
        /// # Safety
        ///
        /// FFI shape. `args_ptr` + `args_len` must describe a
        /// valid byte buffer the host owns for the duration of
        /// the call.
        #[doc(hidden)]
        pub unsafe extern "C" fn __aperio_interactive_auth_impl(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $crate::interactive_auth::interactive_auth_with(args_ptr, args_len, |json| async move {
                $handler(json).await
            })
        }
    };
}

/// Emit the optional `aperio_plugin_discover` symbol — the
/// service-discovery entry point the host's
/// [`plugin_core::PluginManager::discover`] looks up via
/// libloading.
///
/// Sibling of [`declare_interactive_auth!`]: the plugin author
/// writes a single typed handler, the macro emits the
/// crate-mangled typed twin that bridges the raw FFI args to a
/// fresh tokio runtime via [`crate::discover::discover_with`].
/// The matching `#[no_mangle] aperio_plugin_discover` C-ABI
/// export is emitted by [`declare_cdylib_exports!`](crate::declare_cdylib_exports) in the
/// companion `*-cdylib` crate.
///
/// ```ignore
/// async fn run_autodiscover(json: String) -> Result<Vec<u8>, String> {
///     let cfg: MyDiscoverConfig = serde_json::from_str(&json)
///         .map_err(|e| e.to_string())?;
///     let endpoints = my_discover(&cfg.email, &cfg.password)
///         .await
///         .map_err(|e| e.to_string())?;
///     Ok(serde_json::to_vec(&endpoints).unwrap())
/// }
///
/// plugin_sdk::declare_discover! {
///     handler: run_autodiscover,
/// }
/// ```
///
/// At most one `declare_discover!` invocation per crate — the
/// cdylib shell would otherwise emit two copies of
/// `aperio_plugin_discover` and collide at link time.
///
/// ## Memory ownership
///
/// Same contract as [`declare_interactive_auth!`]: `args_ptr`
/// + `args_len` is a host-owned byte buffer valid for the
/// duration of the call; the returned payload bytes are
/// plugin-allocated and the host drains them via the
/// response's `free` fn-pointer right after copying.
#[macro_export]
macro_rules! declare_discover {
    (handler: $handler:path $(,)?) => {
        /// Typed twin of the `aperio_plugin_discover` C-ABI
        /// export. Crate-mangled (static-link safe); the
        /// companion `*-cdylib` crate re-exports it as
        /// `#[no_mangle]` via [`declare_cdylib_exports!`].
        ///
        /// # Safety
        ///
        /// FFI shape. `args_ptr` + `args_len` must describe a
        /// valid byte buffer the host owns for the duration of
        /// the call.
        #[doc(hidden)]
        pub unsafe extern "C" fn __aperio_discover_impl(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $crate::discover::discover_with(args_ptr, args_len, |json| async move {
                $handler(json).await
            })
        }
    };
}

/// Emit the optional `aperio_plugin_import_file` symbol: the plugin reads a
/// file for an import (DESIGN-file-import.md).
///
/// `handler` takes the decoded [`crate::ImportRequest`] and returns what it
/// read as a [`cal_core::FileImport`], or its own sentence for a file it cannot
/// read. The formats themselves are declared in the manifest's `file_imports`;
/// a plugin without this export offers none of them.
#[macro_export]
macro_rules! declare_import_file {
    (handler: $handler:path $(,)?) => {
        /// Typed twin of the `aperio_plugin_import_file` C-ABI export.
        /// Crate-mangled (static-link safe); the companion `*-cdylib` crate
        /// re-exports it as `#[no_mangle]`.
        ///
        /// # Safety
        ///
        /// FFI shape. `args_ptr` + `args_len` must describe a valid byte buffer
        /// the host owns for the duration of the call.
        #[doc(hidden)]
        pub unsafe extern "C" fn __aperio_import_file_impl(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $crate::import_file::import_file_with(args_ptr, args_len, $handler)
        }
    };
}

/// Emit the optional `aperio_plugin_strings` symbol — the escape hatch for a
/// plugin whose translations do not fit a JSON block in its manifest.
///
/// The ordinary way to ship strings is the manifest's `strings` catalogue: it
/// needs no code, a translator can send a pull request against it, and the host
/// can read the language list without loading the library. This exists for the
/// plugin that wants Fluent, gettext, plural rules, or a catalogue it fetches
/// itself.
///
/// `handler` takes a BCP-47 language tag and returns that language's key →
/// string map. The host calls it ONCE per language, caches the answer, and
/// merges it OVER the manifest catalogue — so a plugin can override key by key
/// without restating the ones it is happy with. A handler that has nothing for
/// a language returns an empty map; the manifest and then the verbatim labels
/// take over.
///
/// The manifest must still declare which languages exist, because a language
/// picker has to be drawable before anyone decides which language to ask for.
#[macro_export]
macro_rules! declare_strings {
    (handler: $handler:path $(,)?) => {
        /// Typed twin of the `aperio_plugin_strings` C-ABI export.
        /// Crate-mangled (static-link safe); the companion `*-cdylib` crate
        /// re-exports it as `#[no_mangle]`.
        ///
        /// # Safety
        ///
        /// FFI shape. `args_ptr` + `args_len` must describe a valid byte buffer
        /// the host owns for the duration of the call.
        #[doc(hidden)]
        pub unsafe extern "C" fn __aperio_strings_impl(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $crate::strings::strings_with(args_ptr, args_len, $handler)
        }
    };
}

/// Emit the per-adapter `instance` / `dispatch` /
/// `dispatch_unit` wrapper triplet specialised on a calendar /
/// tasks / contacts / meeting adapter type.
///
/// Each plugin used to define this triplet by hand — ~30 LOC of
/// byte-for-byte boilerplate, the only variation being the
/// adapter type. The macro emits the same shape on demand,
/// delegating each call to the matching plugin-sdk generic
/// ([`crate::instance`](fn@crate::instance), [`crate::cal_dispatch`],
/// [`crate::cal_dispatch_unit`]) so the per-call-site syntax in
/// the plugin's `ffi_*` shims stays untouched (no turbofish
/// noise — the wrappers pin the adapter type).
///
/// ```ignore
/// use plugin_sdk::cal_dispatch_helpers;
///
/// cal_dispatch_helpers!(MyCalendarAdapter);
///
/// unsafe extern "C" fn ffi_list_calendars(h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
///     dispatch(h, |p| async move { p.list_calendars().await })
/// }
/// ```
///
/// At most one invocation per crate — the macro emits items
/// named `instance` / `dispatch` / `dispatch_unit` at the call
/// site's module scope; two invocations would collide.
#[macro_export]
macro_rules! cal_dispatch_helpers {
    ($adapter:ty) => {
        #[allow(dead_code)]
        fn instance<'a>(
            handle: *mut ::std::os::raw::c_void,
        ) -> ::std::result::Result<
            &'a $crate::PluginInstance<$adapter>,
            $crate::plugin_core::ffi::PluginCallResult,
        > {
            $crate::instance::<$adapter>(handle)
        }

        #[allow(dead_code)]
        fn dispatch<T, F, Fut>(
            handle: *mut ::std::os::raw::c_void,
            call: F,
        ) -> $crate::plugin_core::ffi::PluginCallResult
        where
            T: ::serde::Serialize,
            F: ::std::ops::FnOnce(&'static $adapter) -> Fut,
            Fut: ::std::future::Future<Output = $crate::cal_core::error::Result<T>>,
        {
            $crate::cal_dispatch::<$adapter, T, F, Fut>(handle, call)
        }

        #[allow(dead_code)]
        fn dispatch_unit<F, Fut>(
            handle: *mut ::std::os::raw::c_void,
            call: F,
        ) -> $crate::plugin_core::ffi::PluginCallResult
        where
            F: ::std::ops::FnOnce(&'static $adapter) -> Fut,
            Fut: ::std::future::Future<Output = $crate::cal_core::error::Result<()>>,
        {
            $crate::cal_dispatch_unit::<$adapter, F, Fut>(handle, call)
        }
    };
}

/// Sync-adapter sibling of [`cal_dispatch_helpers!`]. Emits the
/// `instance` / `dispatch` / `dispatch_unit` triplet wired to
/// `sync_core::SyncResult` (sync adapters return a different
/// error type than calendar/tasks/contacts ones).
///
/// At most one invocation per crate.
#[macro_export]
macro_rules! sync_dispatch_helpers {
    ($adapter:ty) => {
        #[allow(dead_code)]
        fn instance<'a>(
            handle: *mut ::std::os::raw::c_void,
        ) -> ::std::result::Result<
            &'a $crate::PluginInstance<$adapter>,
            $crate::plugin_core::ffi::PluginCallResult,
        > {
            $crate::instance::<$adapter>(handle)
        }

        #[allow(dead_code)]
        fn dispatch<T, F, Fut>(
            handle: *mut ::std::os::raw::c_void,
            call: F,
        ) -> $crate::plugin_core::ffi::PluginCallResult
        where
            T: ::serde::Serialize,
            F: ::std::ops::FnOnce(&'static $adapter) -> Fut,
            Fut: ::std::future::Future<Output = $crate::sync_core::SyncResult<T>>,
        {
            $crate::sync_dispatch::<$adapter, T, F, Fut>(handle, call)
        }

        #[allow(dead_code)]
        fn dispatch_unit<F, Fut>(
            handle: *mut ::std::os::raw::c_void,
            call: F,
        ) -> $crate::plugin_core::ffi::PluginCallResult
        where
            F: ::std::ops::FnOnce(&'static $adapter) -> Fut,
            Fut: ::std::future::Future<Output = $crate::sync_core::SyncResult<()>>,
        {
            $crate::sync_dispatch_unit::<$adapter, F, Fut>(handle, call)
        }
    };
}

/// Emit the optional `aperio_plugin_probe_host_key` symbol —
/// the TOFU-transport host-key probe entry point the host's
/// [`plugin_core::PluginManager::probe_host_key`] looks up via
/// libloading.
///
/// Sibling of [`declare_discover!`] /
/// [`declare_interactive_auth!`]: the plugin author writes a
/// single typed handler, the macro emits the crate-mangled typed
/// twin that bridges the raw FFI args to a fresh tokio runtime
/// via [`crate::probe_host_key::probe_host_key_with`]. The
/// matching `#[no_mangle] aperio_plugin_probe_host_key` C-ABI
/// export is emitted by [`declare_cdylib_exports!`](crate::declare_cdylib_exports) in the
/// companion `*-cdylib` crate.
///
/// ```ignore
/// async fn run_probe(json: String) -> Result<Vec<u8>, String> {
///     let cfg: MyProbeConfig = serde_json::from_str(&json)
///         .map_err(|e| e.to_string())?;
///     let fingerprint = my_probe(&cfg.host, cfg.port)
///         .await
///         .map_err(|e| e.to_string())?;
///     Ok(serde_json::to_vec(&serde_json::json!({
///         "fingerprint": fingerprint,
///     })).unwrap())
/// }
///
/// plugin_sdk::declare_probe_host_key! {
///     handler: run_probe,
/// }
/// ```
///
/// At most one `declare_probe_host_key!` invocation per crate —
/// the cdylib shell would otherwise emit two copies of
/// `aperio_plugin_probe_host_key` and collide at link time.
///
/// ## Memory ownership
///
/// Same contract as the other declare_* macros: `args_ptr` +
/// `args_len` is a host-owned byte buffer valid for the
/// duration of the call; the returned payload bytes are plugin-
/// allocated and the host drains them via the response's `free`
/// fn-pointer right after copying.
#[macro_export]
macro_rules! declare_probe_host_key {
    (handler: $handler:path $(,)?) => {
        /// Typed twin of the `aperio_plugin_probe_host_key`
        /// C-ABI export. Crate-mangled (static-link safe); the
        /// companion `*-cdylib` crate re-exports it as
        /// `#[no_mangle]` via [`declare_cdylib_exports!`].
        ///
        /// # Safety
        ///
        /// FFI shape. `args_ptr` + `args_len` must describe a
        /// valid byte buffer the host owns for the duration of
        /// the call.
        #[doc(hidden)]
        pub unsafe extern "C" fn __aperio_probe_host_key_impl(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $crate::probe_host_key::probe_host_key_with(args_ptr, args_len, |json| async move {
                $handler(json).await
            })
        }
    };
}

/// Emit the `#[no_mangle]` C-ABI plugin exports in a thin
/// companion `*-cdylib` crate, delegating to the crate-mangled
/// typed accessors that live in the sibling `-plugin` rlib.
///
/// ## Why this exists
///
/// The `-plugin` crates are `rlib`-only so the mobile build can
/// STATICALLY link all N of them into one binary
/// without colliding on duplicate `#[no_mangle]
/// aperio_plugin_create` (and the optional auth symbols) — dlopen
/// is impossible on iOS. The desktop dlopen path still needs
/// those symbols, so each plugin gets a one-file companion
/// `*-cdylib` crate (`crate-type = ["cdylib"]`) whose only job is
/// this macro invocation. The symbols then live exactly once per
/// shared library; the rlibs carry only crate-mangled twins
/// (`build_descriptor` / `DESTROY_FN` / `__aperio_*_impl`).
///
/// ## Arguments (fixed order)
///
///   - `plugin_crate` — path to the `-plugin` rlib crate
///     (e.g. `adapter_google_plugin`). Always calls its
///     `build_descriptor()` + `DESTROY_FN`.
///   - `interactive_auth: yes` — also re-export the OAuth symbol
///     (delegates to `<crate>::__aperio_interactive_auth_impl`).
///   - `discover: yes` — also re-export the Autodiscover symbol.
///   - `probe_host_key: yes` — also re-export the TOFU host-key
///     probe symbol.
///
/// The optional auth lines, when present, must appear in that
/// order. A plugin needs at most one of them today.
///
/// ## Example
///
/// ```ignore
/// // the library around adapter_google_plugin, a crate of its own
/// plugin_sdk::declare_cdylib_exports! {
///     plugin_crate: adapter_google_plugin,
///     interactive_auth: yes,
/// }
/// ```
#[macro_export]
macro_rules! declare_cdylib_exports {
    (
        plugin_crate: $plugin:ident
        $(, interactive_auth: $ia:tt)?
        $(, discover: $disc:tt)?
        $(, probe_host_key: $probe:tt)?
        $(, strings: $strings:tt)?
        $(, import_file: $import:tt)?
        $(,)?
    ) => {
        /// `aperio_plugin_create` (DESIGN.md §20.3) — thin
        /// `#[no_mangle]` wrapper over the rlib's typed
        /// `build_descriptor()`.
        ///
        /// # Safety
        ///
        /// FFI export. Called once by the host right after
        /// `dlopen`.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_create(
        ) -> *mut $crate::plugin_core::AperioPlugin {
            // A panic here would abort the host during `dlopen`. Null is the
            // answer the loader already understands for "this plugin did not
            // produce a descriptor".
            $crate::panic_guard::catching_panics_into(
                "aperio_plugin_create",
                |_| ::core::ptr::null_mut(),
                || $plugin::build_descriptor(),
            )
        }

        /// `aperio_plugin_destroy` (DESIGN.md §20.3).
        ///
        /// # Safety
        ///
        /// `plugin` must be the pointer returned by the preceding
        /// `aperio_plugin_create` call, not yet freed.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_destroy(
            plugin: *mut $crate::plugin_core::AperioPlugin,
        ) {
            $crate::guarded_void("aperio_plugin_destroy", || ($plugin::DESTROY_FN)(plugin))
        }

        /// `aperio_plugin_set_log` — hand the plugin a host log sink.
        /// The host calls this once right after `create`; the plugin
        /// installs a `tracing` subscriber on its own (otherwise
        /// isolated) global dispatcher that forwards every event to
        /// `log`. Emitted unconditionally for every cdylib so all
        /// adapters route their diagnostics to the host log.
        ///
        /// # Safety
        ///
        /// FFI export. `log` must be a valid `'static` host function
        /// pointer (the loader passes one).
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_set_log(
            log: $crate::plugin_core::AperioLogFn,
        ) {
            $crate::guarded_void("aperio_plugin_set_log", || {
                $crate::log_forward::install_log_forwarding(log)
            })
        }

        /// `aperio_plugin_set_host_channel` — hand the plugin a sink for
        /// reports the host did not ask for. The host calls this once right
        /// after `create`. Vtable calls run host→plugin only, so this is the
        /// sole way an adapter can say "the credential I hold has changed",
        /// which an OAuth provider that rotates tokens forces it to say.
        /// Emitted unconditionally: a plugin that never reports simply never
        /// calls it, and a host that predates the export never looks it up.
        ///
        /// # Safety
        ///
        /// FFI export. `sink` must be a valid `'static` host function pointer
        /// (the loader passes one).
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_set_host_channel(
            sink: $crate::plugin_core::abi::AperioHostChannelFn,
        ) {
            $crate::guarded_void("aperio_plugin_set_host_channel", || {
                $crate::host_channel::install_host_channel(sink)
            })
        }

        $($crate::declare_cdylib_exports!(@interactive_auth $plugin, $ia);)?
        $($crate::declare_cdylib_exports!(@discover $plugin, $disc);)?
        $($crate::declare_cdylib_exports!(@probe_host_key $plugin, $probe);)?
        $($crate::declare_cdylib_exports!(@strings $plugin, $strings);)?
        $($crate::declare_cdylib_exports!(@import_file $plugin, $import);)?
    };

    (@import_file $plugin:ident, no) => {};
    (@import_file $plugin:ident, yes) => {
        /// `aperio_plugin_import_file` — this plugin reads files for an
        /// import; delegates to the rlib's typed twin.
        ///
        /// # Safety
        ///
        /// FFI export. `args_ptr` + `args_len` must describe a valid
        /// host-owned byte buffer for the duration of the call.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_import_file(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $plugin::__aperio_import_file_impl(args_ptr, args_len)
        }
    };

    (@strings $plugin:ident, no) => {};
    (@strings $plugin:ident, yes) => {
        /// `aperio_plugin_strings` — this plugin's own text, per language.
        ///
        /// Opt-in: only a plugin that holds its translations somewhere other
        /// than its manifest emits this. The manifest catalogue is the ordinary
        /// way, and the one a translator can contribute to.
        ///
        /// # Safety
        ///
        /// FFI export. `args_ptr` + `args_len` must describe a valid
        /// host-owned byte buffer for the duration of the call.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_strings(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $plugin::__aperio_strings_impl(args_ptr, args_len)
        }
    };

    // ── Internal opt-in arms ─────────────────────────────────
    (@interactive_auth $plugin:ident, no) => {};
    (@interactive_auth $plugin:ident, yes) => {
        /// `aperio_plugin_interactive_auth` — delegates to the
        /// rlib's typed twin.
        ///
        /// # Safety
        ///
        /// FFI export. `args_ptr` + `args_len` must describe a
        /// valid host-owned byte buffer for the call's duration.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_interactive_auth(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $plugin::__aperio_interactive_auth_impl(args_ptr, args_len)
        }
    };

    (@discover $plugin:ident, no) => {};
    (@discover $plugin:ident, yes) => {
        /// `aperio_plugin_discover` — delegates to the rlib's
        /// typed twin.
        ///
        /// # Safety
        ///
        /// FFI export. `args_ptr` + `args_len` must describe a
        /// valid host-owned byte buffer for the call's duration.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_discover(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $plugin::__aperio_discover_impl(args_ptr, args_len)
        }
    };

    (@probe_host_key $plugin:ident, no) => {};
    (@probe_host_key $plugin:ident, yes) => {
        /// `aperio_plugin_probe_host_key` — delegates to the
        /// rlib's typed twin.
        ///
        /// # Safety
        ///
        /// FFI export. `args_ptr` + `args_len` must describe a
        /// valid host-owned byte buffer for the call's duration.
        #[no_mangle]
        pub unsafe extern "C" fn aperio_plugin_probe_host_key(
            args_ptr: *const u8,
            args_len: usize,
        ) -> $crate::plugin_core::ffi::PluginCallResult {
            $plugin::__aperio_probe_host_key_impl(args_ptr, args_len)
        }
    };
}

#[cfg(test)]
mod tests {
    //! The macro-expansion happens inside tests via a sub-module
    //! that uses the macro to declare a no-op plugin. We then
    //! call the generated entry points + assert the descriptor
    //! shape.
    //!
    //! Note: only one `declare_lifecycle!` invocation can exist
    //! per crate because it emits `#[no_mangle]` symbols. The
    //! test crate is the lib's `#[cfg(test)]` build, so the
    //! macros below don't collide with the lib's main code.

    use plugin_core::vtables::CalendarVtable;
    use std::ffi::CStr;

    static TEST_VTABLE: CalendarVtable = CalendarVtable::empty();

    // SAFETY: the macro's safety story is that the host runs
    // create / destroy in a known sequence. We mimic that here.
    crate::declare_lifecycle! {
        id: "com.aperio.test-plugin",
        name: "Test Plugin",
        version: "0.1.0",
        plugin_type: "calendar-adapter",
        vtable: TEST_VTABLE,
        open_instance: none,
        close_instance: none,
    }

    #[test]
    fn descriptor_carries_expected_metadata() {
        // Use the typed accessor rather than a C-ABI export: the
        // `#[no_mangle] aperio_plugin_create` now lives in the
        // companion `*-cdylib` crates (via declare_cdylib_exports!),
        // so declare_lifecycle! emits only this crate-mangled
        // accessor — which is exactly what linked() + the
        // cdylib shell call.
        // SAFETY: the create + destroy contract — call once,
        // free at the end of the test.
        let plugin_ptr = unsafe { build_descriptor() };
        assert!(!plugin_ptr.is_null());
        let descriptor = unsafe { &*plugin_ptr };
        assert_eq!(descriptor.abi_version, plugin_core::ABI_VERSION);
        let id = unsafe { CStr::from_ptr(descriptor.id) }
            .to_str()
            .expect("utf8");
        assert_eq!(id, "com.aperio.test-plugin");
        let name = unsafe { CStr::from_ptr(descriptor.name) }
            .to_str()
            .expect("utf8");
        assert_eq!(name, "Test Plugin");
        let version = unsafe { CStr::from_ptr(descriptor.version) }
            .to_str()
            .expect("utf8");
        assert_eq!(version, "0.1.0");
        let ptype = unsafe { CStr::from_ptr(descriptor.plugin_type) }
            .to_str()
            .expect("utf8");
        assert_eq!(ptype, "calendar-adapter");
        assert!(descriptor.open_instance.is_none());
        assert!(descriptor.close_instance.is_none());
        assert!(!descriptor.vtable.is_null());
        // SAFETY: vtable points at our TEST_VTABLE static
        // (CalendarVtable::empty()).
        let vtable: &CalendarVtable = unsafe { &*(descriptor.vtable as *const CalendarVtable) };
        assert!(vtable.list_calendars.is_none());

        unsafe { DESTROY_FN(plugin_ptr) };
    }

    #[test]
    fn destroy_fn_tolerates_null() {
        // The host's manager always passes a non-null ptr, but
        // defensive null-check belongs in the destructor anyway
        // — no UB if a buggy caller passes null.
        unsafe { DESTROY_FN(std::ptr::null_mut()) };
    }
}
