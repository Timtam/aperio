//! Static plugin registry — the no-dlopen path.
//!
//! The desktop host discovers adapters by scanning a directory and
//! `dlopen`-ing each bundled cdylib (see
//! [`plugin_core::manager::PluginManager::scan_dir`]). iOS forbids
//! `dlopen` of app-bundled code, so the mobile build instead links
//! every adapter's `-plugin` rlib straight into the app binary (now
//! possible since the `#[no_mangle]` C-ABI exports were split out
//! into the separate `*-cdylib` crates — those are never linked
//! here, so the rlibs carry only crate-mangled symbols and don't
//! collide).
//!
//! [`register_all_static`] is the static counterpart to `scan_dir`:
//! for each bundled plugin it parses the crate's own `plugin.json`
//! — read from that crate's `MANIFEST` const, so it is the SAME
//! manifest the desktop ships and the two paths can't drift — and
//! hands the crate-mangled `build_descriptor()` + `DESTROY_FN` to
//! [`plugin_core::manager::PluginManager::register_static`].
//!
//! The manifest arrives through the plugin crate's own public const
//! rather than an `include_bytes!` path into its source directory.
//! That reach only ever worked because the crates are neighbours in
//! one checkout; a cargo dependency hands you the crate, not the
//! directory it was built from.
//!
//! A plugin's interactive-auth, discover, probe-host-key and import
//! hooks are handed over with it ([`plugin_core::manager::StaticHooks`]),
//! so a statically linked plugin answers them through the same C ABI,
//! error objects included, as a loaded library does on the desktop.

#[cfg(feature = "registry")]
use plugin_core::{manager::PluginManager, PluginResult};

/// Register every bundled adapter plugin into `manager` via static
/// linkage instead of `dlopen`.
///
/// The manifests are embedded at compile time from each plugin
/// crate's `plugin.json`, so this list stays in lock-step with what
/// the desktop bundles. Registration is fail-fast: the first plugin
/// whose manifest is incompatible with `manager`'s app version (or
/// whose descriptor is NULL) returns its error and aborts the rest.
///
/// Compiled when any per-adapter feature is enabled (the `static`
/// convenience feature — the default — turns on all 12); with none on,
/// this crate links no `-plugin` rlibs. Each adapter's registration is
/// gated on its own feature, so a consumer (e.g. the mobile cal-ffi)
/// links exactly the adapters it ships.
#[cfg(feature = "registry")]
pub fn register_all_static(manager: &PluginManager) -> PluginResult<()> {
    #[cfg(feature = "caldav")]
    manager.register_linked(adapter_caldav_plugin::linked())?;
    #[cfg(feature = "ical")]
    manager.register_linked(adapter_ical_plugin::linked())?;
    #[cfg(feature = "google")]
    manager.register_linked(adapter_google_plugin::linked())?;
    #[cfg(feature = "microsoft-graph")]
    manager.register_linked(adapter_microsoft_graph_plugin::linked())?;
    #[cfg(feature = "ews")]
    manager.register_linked(adapter_ews_plugin::linked())?;
    #[cfg(feature = "vikunja")]
    manager.register_linked(adapter_vikunja_plugin::linked())?;
    #[cfg(feature = "todoist")]
    manager.register_linked(adapter_todoist_plugin::linked())?;

    // Sync adapters. The folder mirror is not among them: it folded into the
    // built-in store, is linked in like the store, and reaches the orchestrator
    // without a manifest or a vtable — see `host_core::builtin_adapters`.
    #[cfg(feature = "webdav")]
    manager.register_linked(adapter_webdav_plugin::linked())?;
    #[cfg(feature = "ftp")]
    manager.register_linked(adapter_ftp_plugin::linked())?;
    #[cfg(feature = "sftp")]
    manager.register_linked(adapter_sftp_plugin::linked())?;
    #[cfg(feature = "dropbox")]
    manager.register_linked(adapter_dropbox_plugin::linked())?;

    // Video-conferencing adapters.
    //
    // Webex runs its own OAuth against the Meetings API rather than sharing a
    // calendar adapter's tokens, so the auth hook has to be wired for the
    // statically-embedded build too — without it a mobile sign-in has nothing
    // to call.
    #[cfg(feature = "webex")]
    manager.register_linked(adapter_webex_plugin::linked())?;

    Ok(())
}

/// Number of plugins [`register_all_static`] registers. Lets callers
/// (and the integration test) assert the manager is fully populated
/// without hard-coding the count at every site.
#[cfg(feature = "registry")]
pub const BUNDLED_PLUGIN_COUNT: usize = cfg!(feature = "caldav") as usize
    + cfg!(feature = "ical") as usize
    + cfg!(feature = "google") as usize
    + cfg!(feature = "microsoft-graph") as usize
    + cfg!(feature = "ews") as usize
    + cfg!(feature = "vikunja") as usize
    + cfg!(feature = "todoist") as usize
    + cfg!(feature = "webdav") as usize
    + cfg!(feature = "ftp") as usize
    + cfg!(feature = "sftp") as usize
    + cfg!(feature = "dropbox") as usize
    + cfg!(feature = "webex") as usize;
