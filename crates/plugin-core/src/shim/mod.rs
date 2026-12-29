//! Rust-side shim wrappers that implement cal-core / sync-core
//! traits by dispatching across the FFI boundary.
//!
//! One shim per plugin type. Each shim holds an Arc to a
//! [`crate::manager::LoadedPlugin`] and a snapshot of the typed
//! vtable pointers it carries, then implements the corresponding
//! feature trait by:
//!
//!   1. Serialising the typed arguments to JSON.
//!   2. Calling the matching FFI fn through
//!      `tokio::task::spawn_blocking` so a slow plugin can't
//!      stall the async runtime, the instance held until it
//!      returned (`call::run`).
//!   3. Decoding the response bytes, or the error object of a
//!      failure (plugin ABI 6, [`crate::ffi::decode_error`]), back
//!      into Rust types.
//!   4. Releasing the plugin's bytes via the
//!      [`crate::ffi::PluginBytes::free`] function pointer.
//!
//! The kind a failure names (its class, which wins over its status) maps to
//! the error type of the family: calendar, tasks, contacts and
//! videoconference share `call::cal_error` into `cal_core::Error`, the sync
//! shim has `sync_error` into `sync_core::SyncError`.

use tracing::warn;

pub mod calendar;
mod call;
pub mod contacts;
pub mod sync;
pub mod tasks;
pub mod vc;

pub use calendar::FfiCalendarAdapter;
pub(crate) use call::run;
pub use contacts::FfiContactsAdapter;
pub use sync::FfiSyncAdapter;
pub use tasks::FfiTasksAdapter;
pub use vc::FfiVcAdapter;

/// The outer vtable of a loaded plugin, once it is safe to read.
///
/// Every plugin points its single vtable slot at an
/// [`crate::vtables::AdapterVtable`], so there is nothing to decide here: one
/// null check, one layout check, one cast. Which families the plugin actually
/// serves is then a question about the pointers inside, and every shim asks it
/// the same way.
///
/// `None` when the pointer is null or the outer vtable is unreadable. Both mean
/// the same thing to a caller — this plugin cannot be called — so the return
/// stays an `Option`; the reason a read failed is logged here rather than
/// carried, because the loader has already rejected the same plugin loudly and
/// this is the belt to that's braces.
pub(super) fn adapter_vtable(
    plugin: &crate::LoadedPlugin,
) -> Option<crate::vtables::AdapterVtable> {
    let raw = plugin.vtable_ptr();
    if raw.is_null() {
        return None;
    }
    // SAFETY: the ABI contract makes this an `AdapterVtable`, and `read_vtable`
    // reads only the two-field header until it knows how far the plugin's own
    // struct goes. It refuses a revision this host does not know, which is why
    // nothing here checks the version itself.
    match unsafe { crate::vtables::read_vtable(raw as *const crate::vtables::AdapterVtable) } {
        Ok(vtable) => Some(vtable),
        Err(why) => {
            warn!(
                plugin_id = %plugin.manifest.id,
                %why,
                "refusing to wrap the plugin: its outer vtable is unreadable",
            );
            None
        }
    }
}
